<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model;
use ApiPlatform\OpenApi\OpenApi;
use App\Shared\Application\Provider\OAuthSupportedProvidersProvider;
use ArrayObject;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

final class OAuthSocialCallbackEndpointFactory implements EndpointFactoryInterface
{
    private const ACCESS_TOKEN_PLACEHOLDER = '<ACCESS_TOKEN_PLACEHOLDER>';
    private const REFRESH_TOKEN_PLACEHOLDER = '<REFRESH_TOKEN_PLACEHOLDER>';
    private const AUTH_COOKIE_EXAMPLE = <<<'COOKIE'
__Host-auth_token=<ACCESS_TOKEN_PLACEHOLDER>; Path=/; Secure; HttpOnly; SameSite=Lax
COOKIE;
    private const LINK_REDIRECT_EXAMPLE
        = 'https://app.example.com/settings/social-networks?social_link=linked&provider=github';
    private const CONFLICT_ERROR_CODES = [
        'duplicate_email',
        'unconfirmed_account_link',
        'social_identity_unlinked',
        'provider_already_linked',
        'provider_account_already_linked',
    ];
    private const UNPROCESSABLE_ENTITY_ERROR_CODES = [
        'invalid_state',
        'provider_email_unavailable',
        'unverified_provider_email',
    ];
    private const PROBLEM_RESPONSE_SPECS = [
        HttpResponse::HTTP_BAD_REQUEST => [
            'status' => HttpResponse::HTTP_BAD_REQUEST,
            'detail' => 'Provider mismatch: expected github, got google',
            'errorCode' => 'provider_mismatch',
            'supportedErrorCodes' => [],
        ],
        HttpResponse::HTTP_CONFLICT => [
            'status' => HttpResponse::HTTP_CONFLICT,
            'detail' => 'Email address matches multiple local users; automatic linking is blocked.',
            'errorCode' => 'duplicate_email',
            'supportedErrorCodes' => self::CONFLICT_ERROR_CODES,
        ],
        HttpResponse::HTTP_UNPROCESSABLE_ENTITY => [
            'status' => HttpResponse::HTTP_UNPROCESSABLE_ENTITY,
            'detail' => 'Invalid or already consumed OAuth state',
            'errorCode' => 'invalid_state',
            'supportedErrorCodes' => self::UNPROCESSABLE_ENTITY_ERROR_CODES,
        ],
        HttpResponse::HTTP_SERVICE_UNAVAILABLE => [
            'status' => HttpResponse::HTTP_SERVICE_UNAVAILABLE,
            'detail' => 'OAuth provider github error: Mock provider token exchange failed.',
            'errorCode' => 'provider_unavailable',
            'supportedErrorCodes' => [],
        ],
    ];

    private const CALLBACK_PARAMETERS = [
        [
            'name' => 'code',
            'in' => 'query',
            'description' => [
                'Authorization code received from the provider.',
                'Absent when the user refused the consent screen.',
            ],
            'required' => false,
            'example' => 'provider-code-123',
        ],
        [
            'name' => 'error',
            'in' => 'query',
            'description' => [
                'Sent by the provider instead of `code` when the user refuses the',
                'consent screen (`access_denied`).',
                'Any other value is rejected as missing parameters.',
            ],
            'required' => false,
            'example' => 'access_denied',
        ],
        [
            'name' => 'state',
            'in' => 'query',
            'description' => ['OAuth state value received from the provider.'],
            'required' => true,
            'example' => 'state-123',
        ],
        [
            'name' => 'oauth_flow_binding',
            'in' => 'cookie',
            'description' => [
                'Short-lived flow-binding cookie created by the initiate endpoint.',
            ],
            'required' => true,
            'example' => 'abc123',
        ],
    ];

    private string $endpointUri = '/auth/social/{provider}/callback';
    /** @var list<string> */
    private array $supportedProviders;

    public function __construct(
        string $apiPrefix,
        OAuthSupportedProvidersProvider $supportedProvidersProvider,
    ) {
        $this->endpointUri = $apiPrefix . $this->endpointUri;
        $this->supportedProviders = $supportedProvidersProvider->supportedProviders();
    }

    #[\Override]
    public function createEndpoint(OpenApi $openApi): void
    {
        $openApi->getPaths()->addPath(
            $this->endpointUri,
            new Model\PathItem(
                summary: 'Handle social OAuth callback',
                description: 'Completes the social OAuth sign-in flow.',
                get: $this->createOperation(),
            ),
        );
    }

    private function createProviderParameter(): Model\Parameter
    {
        return new Model\Parameter(
            name: 'provider',
            in: 'path',
            description: 'Supported social OAuth provider.',
            required: true,
            schema: [
                'type' => 'string',
                'enum' => $this->supportedProviders,
            ],
            example: 'github',
        );
    }

    /**
     * @param array{
     *     name: string,
     *     in: string,
     *     description: list<string>,
     *     required: bool,
     *     example: string
     * } $definition
     */
    private function createCallbackParameter(array $definition): Model\Parameter
    {
        return new Model\Parameter(
            name: $definition['name'],
            in: $definition['in'],
            description: implode(' ', $definition['description']),
            required: $definition['required'],
            schema: ['type' => 'string'],
            example: $definition['example'],
        );
    }

    /**
     * @return array<int, Model\Response>
     *
     * @psalm-return array{
     *     200: Model\Response,
     *     302: Model\Response,
     *     400: Model\Response,
     *     409: Model\Response,
     *     422: Model\Response,
     *     503: Model\Response
     * }
     */
    private function createResponses(): array
    {
        $responses = [
            HttpResponse::HTTP_OK => $this->createSuccessResponse(),
            HttpResponse::HTTP_FOUND => $this->createLinkRedirectResponse(),
        ];

        foreach (self::PROBLEM_RESPONSE_SPECS as $status => $responseSpec) {
            $responses[$status] = $this->createProblemResponse(
                $responseSpec['status'],
                $responseSpec['detail'],
                $responseSpec['errorCode'],
                $responseSpec['supportedErrorCodes'],
            );
        }

        return $responses;
    }

    private function createSuccessResponse(): Model\Response
    {
        return new Model\Response(
            description: 'Direct sign-in or pending 2FA response.',
            content: $this->createSuccessContent(),
            headers: $this->createSuccessHeaders(),
        );
    }

    private function createLinkRedirectResponse(): Model\Response
    {
        return new Model\Response(
            description: 'Link flow result: redirect to the frontend, no tokens are issued.',
            headers: new ArrayObject([
                'Location' => [
                    'description' => 'Frontend URL carrying the social_link result code.',
                    'schema' => [
                        'type' => 'string',
                        'format' => 'uri',
                    ],
                    'example' => self::LINK_REDIRECT_EXAMPLE,
                ],
                'Cache-Control' => $this->createCacheControlHeader(),
                'Pragma' => $this->createPragmaHeader(),
            ]),
        );
    }

    /**
     * @param list<string> $supportedErrorCodes
     */
    private function createProblemResponse(
        int $status,
        string $detail,
        string $errorCode,
        array $supportedErrorCodes = [],
    ): Model\Response {
        return new Model\Response(
            description: 'RFC 7807 problem response.',
            content: new ArrayObject([
                'application/problem+json' => $this->createProblemMediaType(
                    $status,
                    $detail,
                    $errorCode,
                    $supportedErrorCodes,
                ),
            ]),
        );
    }

    private function createOperation(): Model\Operation
    {
        return new Model\Operation(
            operationId: 'oauth_social_callback_get',
            summary: 'Handle social OAuth callback',
            description: $this->createOperationDescription(),
            tags: ['OAuth'],
            parameters: $this->createParameters(),
            responses: $this->createResponses(),
            security: [],
        );
    }

    private function createOperationDescription(): string
    {
        return implode(
            ' ',
            [
                'Consumes the OAuth state, exchanges the provider code,',
                'requires the flow-binding cookie from the initiate redirect,',
                'and returns either tokens or a pending 2FA session.',
                'A link flow started by a signed-in user redirects to the frontend',
                'with a result code instead and issues no tokens.',
            ],
        );
    }

    /**
     * @return array<int, Model\Parameter>
     */
    private function createParameters(): array
    {
        return [
            $this->createProviderParameter(),
            ...array_map($this->createCallbackParameter(...), self::CALLBACK_PARAMETERS),
        ];
    }

    private function createSuccessContent(): ArrayObject
    {
        return new ArrayObject([
            'application/json' => new Model\MediaType(
                schema: $this->createSuccessSchema(),
                example: $this->createSuccessExample(),
            ),
        ]);
    }

    private function createSuccessSchema(): ArrayObject
    {
        return new ArrayObject([
            'oneOf' => [
                $this->createDirectSignInSuccessSchema(),
                $this->createPendingTwoFactorSuccessSchema(),
            ],
        ]);
    }

    private function createDirectSignInSuccessSchema(): ArrayObject
    {
        return new ArrayObject([
            'type' => 'object',
            'properties' => [
                '2fa_enabled' => [
                    'type' => 'boolean',
                    'enum' => [false],
                ],
                'access_token' => ['type' => 'string'],
                'refresh_token' => ['type' => 'string'],
            ],
            'required' => ['2fa_enabled', 'access_token', 'refresh_token'],
        ]);
    }

    private function createPendingTwoFactorSuccessSchema(): ArrayObject
    {
        return new ArrayObject([
            'type' => 'object',
            'properties' => [
                '2fa_enabled' => [
                    'type' => 'boolean',
                    'enum' => [true],
                ],
                'pending_session_id' => ['type' => 'string'],
            ],
            'required' => ['2fa_enabled', 'pending_session_id'],
        ]);
    }

    /**
     * @return array<string, bool|string>
     */
    private function createSuccessExample(): array
    {
        return [
            '2fa_enabled' => false,
            'access_token' => self::ACCESS_TOKEN_PLACEHOLDER,
            'refresh_token' => self::REFRESH_TOKEN_PLACEHOLDER,
        ];
    }

    private function createSuccessHeaders(): ArrayObject
    {
        return new ArrayObject([
            'Set-Cookie' => $this->createAuthCookieHeader(),
            'Cache-Control' => $this->createCacheControlHeader(),
            'Pragma' => $this->createPragmaHeader(),
        ]);
    }

    /**
     * @return array{
     *     description: string,
     *     schema: array{type: string},
     *     example: string
     * }
     */
    private function createAuthCookieHeader(): array
    {
        return [
            'description' => 'Issued when 2FA is not required.',
            'schema' => ['type' => 'string'],
            'example' => self::AUTH_COOKIE_EXAMPLE,
        ];
    }

    /**
     * @return array{
     *     description: string,
     *     schema: array{type: string},
     *     example: string
     * }
     */
    private function createCacheControlHeader(): array
    {
        return [
            'description' => 'Cache control policy.',
            'schema' => ['type' => 'string'],
            'example' => 'no-store',
        ];
    }

    /**
     * @return array{
     *     description: string,
     *     schema: array{type: string},
     *     example: string
     * }
     */
    private function createPragmaHeader(): array
    {
        return [
            'description' => 'Legacy cache control policy.',
            'schema' => ['type' => 'string'],
            'example' => 'no-cache',
        ];
    }

    /**
     * @param list<string> $supportedErrorCodes
     */
    private function createProblemMediaType(
        int $status,
        string $detail,
        string $errorCode,
        array $supportedErrorCodes = [],
    ): Model\MediaType {
        return new Model\MediaType(
            schema: $this->createProblemSchema($supportedErrorCodes),
            example: $this->createProblemExample($status, $detail, $errorCode),
        );
    }

    /**
     * @param list<string> $supportedErrorCodes
     */
    private function createProblemSchema(array $supportedErrorCodes = []): ArrayObject
    {
        $errorCodeSchema = ['type' => 'string'];
        if ($supportedErrorCodes !== []) {
            $errorCodeSchema['enum'] = $supportedErrorCodes;
        }

        return new ArrayObject([
            'type' => 'object',
            'properties' => [
                'type' => ['type' => 'string'],
                'title' => ['type' => 'string'],
                'detail' => ['type' => 'string'],
                'status' => ['type' => 'integer'],
                'error_code' => $errorCodeSchema,
            ],
            'required' => ['type', 'title', 'detail', 'status', 'error_code'],
        ]);
    }

    /**
     * @return array{
     *     type: string,
     *     title: string,
     *     detail: string,
     *     status: int,
     *     error_code: string
     * }
     */
    private function createProblemExample(
        int $status,
        string $detail,
        string $errorCode,
    ): array {
        return [
            'type' => sprintf('/errors/%d', $status),
            'title' => 'An error occurred',
            'detail' => $detail,
            'status' => $status,
            'error_code' => $errorCode,
        ];
    }
}
