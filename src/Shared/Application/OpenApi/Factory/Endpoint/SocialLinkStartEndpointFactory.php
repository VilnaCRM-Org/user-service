<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model;
use ApiPlatform\OpenApi\OpenApi;
use App\Shared\Application\Provider\OAuthSupportedProvidersProvider;
use ArrayObject;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

final class SocialLinkStartEndpointFactory implements EndpointFactoryInterface
{
    private const FLOW_COOKIE_EXAMPLE
        = 'oauth_flow_binding=abc123; Path=/api/auth/social; Secure; HttpOnly; SameSite=Lax';
    private const AUTHORIZATION_URL_EXAMPLE
        = 'https://oauth.mock.example/github/authorize?state=abc123';
    private const PROBLEM_RESPONSE_SPECS = [
        HttpResponse::HTTP_BAD_REQUEST => [
            'detail' => 'The requested authentication provider is not supported.',
            'errorCode' => 'unsupported_provider',
        ],
        HttpResponse::HTTP_UNAUTHORIZED => [
            'detail' => 'Authentication required.',
            'errorCode' => null,
        ],
        HttpResponse::HTTP_FORBIDDEN => [
            'detail' => 'Re-authentication required.',
            'errorCode' => null,
        ],
        HttpResponse::HTTP_CONFLICT => [
            'detail' => 'This provider is already linked to your account.',
            'errorCode' => 'provider_already_linked',
        ],
        HttpResponse::HTTP_TOO_MANY_REQUESTS => [
            'detail' => 'Rate limit exceeded. Please try again later.',
            'errorCode' => null,
        ],
    ];

    private string $endpointUri = '/social-identities/{provider}/link';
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
        $openApi->getPaths()->addPath($this->endpointUri, $this->createPathItem());
    }

    private function createPathItem(): Model\PathItem
    {
        return new Model\PathItem(
            summary: 'Start linking a social provider',
            description: 'Returns the provider authorization URL for a signed-in user.',
            post: $this->createOperation(),
        );
    }

    private function createOperation(): Model\Operation
    {
        return new Model\Operation(
            operationId: 'social_link_start_post',
            summary: 'Start linking a social provider',
            description: implode(' ', [
                'Requires a signed-in user with a recent sign-in and, when two-factor is enabled,',
                'a valid `twoFactorCode`. Call it with credentials included, so the',
                'browser keeps the flow-binding cookie. Records the user in the',
                'OAuth state, sets the flow-binding cookie and returns the provider',
                'authorization URL. The callback of this flow links the provider account to',
                'that user, issues no tokens and redirects to the frontend with a result code.',
            ]),
            tags: ['OAuth'],
            parameters: [$this->createProviderParameter()],
            requestBody: $this->createRequestBody(),
            responses: $this->createResponses(),
        );
    }

    private function createRequestBody(): Model\RequestBody
    {
        return new Model\RequestBody(
            description: 'Second factor, required when two-factor authentication is enabled.',
            content: new ArrayObject([
                'application/json' => new Model\MediaType(
                    schema: new ArrayObject([
                        'type' => 'object',
                        'properties' => [
                            'twoFactorCode' => ['type' => 'string', 'example' => '123456'],
                        ],
                    ]),
                ),
            ]),
            required: false,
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
     * @return array<int, Model\Response>
     */
    private function createResponses(): array
    {
        $responses = [
            HttpResponse::HTTP_OK => $this->createSuccessResponse(),
        ];

        foreach (self::PROBLEM_RESPONSE_SPECS as $status => $responseSpec) {
            $responses[$status] = $this->createProblemResponse(
                $status,
                $responseSpec['detail'],
                $responseSpec['errorCode'],
            );
        }

        return $responses;
    }

    private function createSuccessResponse(): Model\Response
    {
        return new Model\Response(
            description: 'Authorization URL of the provider.',
            content: new ArrayObject([
                'application/json' => new Model\MediaType(
                    schema: new ArrayObject([
                        'type' => 'object',
                        'properties' => [
                            'authorization_url' => ['type' => 'string', 'format' => 'uri'],
                        ],
                        'required' => ['authorization_url'],
                    ]),
                    example: ['authorization_url' => self::AUTHORIZATION_URL_EXAMPLE],
                ),
            ]),
            headers: $this->createSuccessHeaders(),
        );
    }

    private function createSuccessHeaders(): ArrayObject
    {
        return new ArrayObject([
            'Set-Cookie' => [
                'description' => 'Short-lived flow-binding cookie.',
                'schema' => ['type' => 'string'],
                'example' => self::FLOW_COOKIE_EXAMPLE,
            ],
            'Cache-Control' => [
                'description' => 'Cache control policy.',
                'schema' => ['type' => 'string'],
                'example' => 'no-store',
            ],
        ]);
    }

    private function createProblemResponse(
        int $status,
        string $detail,
        ?string $errorCode,
    ): Model\Response {
        return new Model\Response(
            description: 'RFC 7807 problem response.',
            content: new ArrayObject([
                'application/problem+json' => new Model\MediaType(
                    schema: $this->createProblemSchema(),
                    example: $this->createProblemExample($status, $detail, $errorCode),
                ),
            ]),
        );
    }

    private function createProblemSchema(): ArrayObject
    {
        return new ArrayObject([
            'type' => 'object',
            'properties' => [
                'type' => ['type' => 'string'],
                'title' => ['type' => 'string'],
                'detail' => ['type' => 'string'],
                'status' => ['type' => 'integer'],
            ],
            'required' => ['type', 'title', 'detail', 'status'],
        ]);
    }

    /**
     * @return array<string, int|string>
     */
    private function createProblemExample(
        int $status,
        string $detail,
        ?string $errorCode,
    ): array {
        $example = [
            'type' => sprintf('/errors/%d', $status),
            'title' => 'An error occurred',
            'detail' => $detail,
            'status' => $status,
        ];

        if ($errorCode !== null) {
            $example['error_code'] = $errorCode;
        }

        return $example;
    }
}
