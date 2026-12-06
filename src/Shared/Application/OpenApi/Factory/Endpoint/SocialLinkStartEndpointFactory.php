<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model;
use ApiPlatform\OpenApi\OpenApi;
use App\Shared\Application\OpenApi\Factory\Response\UnauthorizedResponseFactory;
use App\Shared\Application\Provider\OAuthSupportedProvidersProvider;
use ArrayObject;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

final class SocialLinkStartEndpointFactory implements EndpointFactoryInterface
{
    private const FLOW_COOKIE_EXAMPLE
        = 'oauth_flow_binding=abc123; Path=/api/auth/social; Secure; HttpOnly; SameSite=Lax';
    private const AUTHORIZATION_URL_EXAMPLE
        = 'https://oauth.mock.example/github/authorize?state=abc123';
    private const RFC_2616_TYPE = 'https://tools.ietf.org/html/rfc2616#section-10';
    private const PROBLEM_RESPONSE_SPECS = [
        HttpResponse::HTTP_BAD_REQUEST => [
            'type' => '/errors/400',
            'title' => 'An error occurred',
            'detail' => 'The requested authentication provider is not supported.',
            'errorCode' => 'unsupported_provider',
        ],
        HttpResponse::HTTP_FORBIDDEN => [
            'type' => self::RFC_2616_TYPE,
            'title' => 'An error occurred',
            'detail' => 'Re-authentication required.',
            'errorCode' => null,
        ],
        HttpResponse::HTTP_CONFLICT => [
            'type' => '/errors/409',
            'title' => 'An error occurred',
            'detail' => 'This provider is already linked to your account.',
            'errorCode' => 'provider_already_linked',
        ],
        HttpResponse::HTTP_TOO_MANY_REQUESTS => [
            'type' => '/errors/429',
            'title' => 'Too Many Requests',
            'detail' => 'Rate limit exceeded. Please try again later.',
            'errorCode' => null,
        ],
    ];

    private string $endpointUri = '/social-identities/{provider}/link';
    /** @var list<string> */
    private array $supportedProviders;
    private Model\Response $unauthorizedResponse;

    public function __construct(
        string $apiPrefix,
        OAuthSupportedProvidersProvider $supportedProvidersProvider,
        UnauthorizedResponseFactory $unauthorizedResponseFactory,
    ) {
        $this->endpointUri = $apiPrefix . $this->endpointUri;
        $this->unauthorizedResponse = $unauthorizedResponseFactory->getResponse();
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
                'a valid `twoFactorCode` (a wrong code answers 401, `Invalid two-factor code.`).',
                'Call it with credentials included, so the',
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
            HttpResponse::HTTP_UNAUTHORIZED => $this->unauthorizedResponse,
        ];

        foreach (self::PROBLEM_RESPONSE_SPECS as $status => $responseSpec) {
            $responses[$status] = $this->createProblemResponse($status, $responseSpec);
        }

        ksort($responses);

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

    /**
     * @param array{type: string, title: string, detail: string, errorCode: ?string} $spec
     */
    private function createProblemResponse(int $status, array $spec): Model\Response
    {
        return new Model\Response(
            description: 'RFC 7807 problem response.',
            content: new ArrayObject([
                'application/problem+json' => new Model\MediaType(
                    schema: $this->createProblemSchema(),
                    example: $this->createProblemExample($status, $spec),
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
                'error_code' => ['type' => 'string'],
            ],
            'required' => ['type', 'title', 'detail', 'status'],
        ]);
    }

    /**
     * @param array{type: string, title: string, detail: string, errorCode: ?string} $spec
     *
     * @return array<string, int|string>
     */
    private function createProblemExample(int $status, array $spec): array
    {
        $example = [
            'type' => $spec['type'],
            'title' => $spec['title'],
            'detail' => $spec['detail'],
            'status' => $status,
        ];

        if ($spec['errorCode'] !== null) {
            $example['error_code'] = $spec['errorCode'];
        }

        return $example;
    }
}
