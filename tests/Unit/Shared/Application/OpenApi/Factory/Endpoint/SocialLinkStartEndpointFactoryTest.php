<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model\PathItem;
use ApiPlatform\OpenApi\Model\Paths;
use ApiPlatform\OpenApi\Model\Response;
use ApiPlatform\OpenApi\OpenApi;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Shared\Application\OpenApi\Factory\Endpoint\SocialLinkStartEndpointFactory;
use App\Shared\Application\OpenApi\Factory\Response\UnauthorizedResponseFactory;
use App\Shared\Application\Provider\OAuthSupportedProvidersProvider;
use App\Shared\Domain\Collection\OAuthProviderNameCollection;
use App\Tests\Unit\UnitTestCase;

final class SocialLinkStartEndpointFactoryTest extends UnitTestCase
{
    public function testCreateEndpointAddsAuthenticatedPostOperation(): void
    {
        $pathItem = $this->createPathItem();

        $this->assertNull($pathItem->getGet());
        $operation = $pathItem->getPost();
        $this->assertNotNull($operation);
        $this->assertSame('social_link_start_post', $operation->getOperationId());
        $this->assertSame(['OAuth'], $operation->getTags());
        $this->assertNull($operation->getSecurity(), 'inherits the global OAuth2 security');
    }

    public function testCreateEndpointDocumentsTheProviderParameter(): void
    {
        $parameters = $this->createPathItem()->getPost()?->getParameters() ?? [];

        $this->assertCount(1, $parameters);
        $this->assertSame('provider', $parameters[0]->getName());
        $this->assertSame('path', $parameters[0]->getIn());
        $this->assertTrue($parameters[0]->getRequired());
        $this->assertSame(
            ['type' => 'string', 'enum' => ['github', 'google', 'facebook', 'twitter']],
            $parameters[0]->getSchema()
        );
    }

    public function testCreateEndpointDocumentsTheOptionalTwoFactorBody(): void
    {
        $operation = $this->createPathItem()->getPost();

        $body = $operation?->getRequestBody();
        $this->assertNotNull($body);
        $this->assertFalse($body->getRequired());
        $schema = $body->getContent()['application/json']->getSchema();
        $this->assertSame('string', $schema['properties']['twoFactorCode']['type']);
        $this->assertStringContainsString(
            'credentials included',
            (string) $operation->getDescription()
        );
    }

    public function testCreateEndpointDocumentsSuccessWithCookieAndNoRedirect(): void
    {
        $responses = $this->createPathItem()->getPost()?->getResponses() ?? [];

        $this->assertArrayNotHasKey(302, $responses);
        $success = $responses[200];
        $this->assertArrayHasKey('Set-Cookie', $success->getHeaders());
        $this->assertArrayHasKey('Cache-Control', $success->getHeaders());
        $media = $success->getContent()['application/json'];
        $example = $media->getExample();
        $this->assertSame(
            'https://oauth.mock.example/github/authorize?state=abc123',
            $example['authorization_url']
        );
        $this->assertSame(['authorization_url'], $media->getSchema()['required']);
    }

    public function testCreateEndpointDocumentsEveryRefusal(): void
    {
        $responses = $this->createPathItem()->getPost()?->getResponses() ?? [];

        $this->assertSame([200, 400, 401, 403, 409, 429], array_keys($responses));
        $this->assertProblem($responses[400], 'unsupported_provider');
        $this->assertProblem($responses[409], 'provider_already_linked');
        $this->assertProblem($responses[403], null);
        $this->assertProblem($responses[429], null);
        $forbidden = $responses[403]->getContent()['application/problem+json']->getExample();
        $this->assertSame('Re-authentication required.', $forbidden['detail']);
        $this->assertSame('https://tools.ietf.org/html/rfc2616#section-10', $forbidden['type']);
        $limited = $responses[429]->getContent()['application/problem+json']->getExample();
        $this->assertSame('Too Many Requests', $limited['title']);
        $this->assertSame('/errors/429', $limited['type']);
    }

    public function testTheUnauthorizedResponseIsTheSharedOne(): void
    {
        $responses = $this->createPathItem()->getPost()?->getResponses() ?? [];

        $description = $responses[401]->getDescription();
        $this->assertSame('Unauthorized from the shared factory', $description);
    }

    public function testTheProblemSchemaDocumentsTheErrorCode(): void
    {
        $responses = $this->createPathItem()->getPost()?->getResponses() ?? [];

        $schema = $responses[409]->getContent()['application/problem+json']->getSchema();
        $this->assertSame(['type' => 'string'], $schema['properties']['error_code']);
        $this->assertNotContains('error_code', $schema['required']);
    }

    private function assertProblem(Response $response, ?string $code): void
    {
        $example = $response->getContent()['application/problem+json']->getExample();
        $this->assertSame($code, $example['error_code'] ?? null);
    }

    private function createPathItem(): PathItem
    {
        $captured = null;
        $paths = $this->createMock(Paths::class);
        $paths->expects($this->once())
            ->method('addPath')
            ->with('/api/social-identities/{provider}/link', $this->callback(
                static function (PathItem $pathItem) use (&$captured): bool {
                    $captured = $pathItem;

                    return true;
                }
            ));
        $openApi = $this->createMock(OpenApi::class);
        $openApi->method('getPaths')->willReturn($paths);

        $unauthorized = $this->createMock(UnauthorizedResponseFactory::class);
        $unauthorized->method('getResponse')
            ->willReturn(new Response(description: 'Unauthorized from the shared factory'));

        (new SocialLinkStartEndpointFactory('/api', $this->createProviders(), $unauthorized))
            ->createEndpoint($openApi);

        $this->assertInstanceOf(PathItem::class, $captured);

        return $captured;
    }

    private function createProviders(): OAuthSupportedProvidersProvider
    {
        $names = array_map(
            static fn (string $name): OAuthProvider => OAuthProvider::fromString($name),
            ['github', 'google', 'facebook', 'twitter'],
        );

        return new OAuthSupportedProvidersProvider(new OAuthProviderNameCollection($names));
    }
}
