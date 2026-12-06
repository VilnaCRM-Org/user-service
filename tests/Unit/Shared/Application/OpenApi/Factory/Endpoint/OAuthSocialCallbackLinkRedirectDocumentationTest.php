<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model\PathItem;
use ApiPlatform\OpenApi\Model\Paths;
use ApiPlatform\OpenApi\OpenApi;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Shared\Application\OpenApi\Factory\Endpoint\OAuthSocialCallbackEndpointFactory;
use App\Shared\Application\Provider\OAuthSupportedProvidersProvider;
use App\Shared\Domain\Collection\OAuthProviderNameCollection;
use App\Tests\Unit\UnitTestCase;

final class OAuthSocialCallbackLinkRedirectDocumentationTest extends UnitTestCase
{
    public function testCallbackDocumentsTheLinkFlowRedirect(): void
    {
        $operation = $this->createPathItem()->getGet();
        $this->assertNotNull($operation);
        $responses = $operation->getResponses();

        $this->assertSame([200, 302, 400, 409, 422, 503], array_keys($responses));
        $redirect = $responses[302];
        $this->assertSame(
            'Link flow result: redirect to the frontend, no tokens are issued.',
            $redirect->getDescription()
        );
        $headers = $redirect->getHeaders();
        $this->assertSame(
            ['Location', 'Cache-Control', 'Pragma'],
            array_keys($headers->getArrayCopy())
        );
        $this->assertSame('no-cache', $headers['Pragma']['example']);
        $this->assertSame('uri', $headers['Location']['schema']['format']);
        $this->assertStringContainsString('social_link=linked', $headers['Location']['example']);
        $this->assertNull($redirect->getContent());
    }

    public function testACancelledConsentIsADocumentedRequestWithoutCode(): void
    {
        $parameters = [];
        foreach ($this->createPathItem()->getGet()?->getParameters() ?? [] as $parameter) {
            $parameters[$parameter->getName()] = $parameter;
        }

        $this->assertFalse($parameters['code']->getRequired());
        $this->assertSame('query', $parameters['error']->getIn());
        $this->assertFalse($parameters['error']->getRequired());
        $this->assertSame('access_denied', $parameters['error']->getExample());
        $this->assertTrue($parameters['state']->getRequired());
    }

    public function testTheConflictDocumentsEveryRefusalOfTheCallback(): void
    {
        $content = $this->createPathItem()->getGet()?->getResponses()[409]->getContent();

        $schema = $content['application/problem+json']->getSchema();
        $this->assertSame(
            [
                'duplicate_email',
                'unconfirmed_account_link',
                'social_identity_unlinked',
                'provider_already_linked',
                'provider_account_already_linked',
            ],
            $schema['properties']['error_code']['enum']
        );
    }

    public function testCallbackDescriptionMentionsTheLinkFlow(): void
    {
        $description = (string) $this->createPathItem()->getGet()?->getDescription();

        $this->assertStringContainsString('link flow', $description);
        $this->assertStringContainsString('issues no tokens', $description);
    }

    private function createPathItem(): PathItem
    {
        $captured = null;
        $paths = $this->createMock(Paths::class);
        $paths->method('addPath')->willReturnCallback(
            static function (string $path, PathItem $pathItem) use (&$captured): Paths {
                $captured = $pathItem;

                return new Paths();
            }
        );
        $openApi = $this->createMock(OpenApi::class);
        $openApi->method('getPaths')->willReturn($paths);

        (new OAuthSocialCallbackEndpointFactory('/api', new OAuthSupportedProvidersProvider(
            new OAuthProviderNameCollection([OAuthProvider::fromString('github')]),
        )))->createEndpoint($openApi);

        $this->assertInstanceOf(PathItem::class, $captured);

        return $captured;
    }
}
