<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Normalizer;

use App\Shared\Application\Normalizer\NotFoundExceptionNormalizer;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Error\Error;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Contracts\Translation\TranslatorInterface;

final class NotFoundExceptionNormalizerTest extends UnitTestCase
{
    private TranslatorInterface $translatorMock;
    private NotFoundExceptionNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->translatorMock =
            $this->createMock(TranslatorInterface::class);
        $this->normalizer =
            new NotFoundExceptionNormalizer($this->translatorMock);
    }

    public function testNormalize(): void
    {
        $id = $this->faker->uuid();
        $errorText = $this->faker->word();
        $this->translatorMock->expects($this->once())
            ->method('trans')
            ->with(
                'error.not.found.graphql',
                ['id' => $id]
            )->willReturn('Item ' . $id . ' not found.');

        $exception = new NotFoundHttpException('Item ' . $id . ' not found.');
        $error = new Error(message: $errorText, previous: $exception);

        $normalizedError = $this->normalizer->normalize($error);

        $this->assertArrayHasKey('message', $normalizedError);
        $this->assertEquals(
            'Item ' . $id . ' not found.',
            $normalizedError['message']
        );
    }

    public function testNormalizeUserIriGetsUserNotFoundCode(): void
    {
        $this->translatorMock->method('trans')->willReturn('translated');
        $iri = '"/api/users/' . $this->faker->uuid() . '"';
        $error = new Error(
            message: $this->faker->word(),
            path: ['deleteUser'],
            previous: new NotFoundHttpException('Item ' . $iri . ' not found.')
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame('translated', $normalized['message']);
        $this->assertSame(['deleteUser'], $normalized['path']);
        $this->assertSame(
            ['code' => 'USER_NOT_FOUND', 'status' => 404],
            $normalized['extensions']
        );
    }

    public function testNormalizeOtherItemGetsGenericNotFoundCode(): void
    {
        $this->translatorMock->method('trans')->willReturn('translated');
        $error = new Error(
            message: $this->faker->word(),
            previous: new NotFoundHttpException(
                'Item "/api/oauth/clients/1" not found.'
            )
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame(
            ['code' => 'NOT_FOUND', 'status' => 404],
            $normalized['extensions']
        );
    }

    public function testNormalizeKeepsExtensionsAlreadyOnTheError(): void
    {
        $this->translatorMock->method('trans')->willReturn('translated');
        $error = new Error(
            message: $this->faker->word(),
            extensions: ['category' => 'graphql'],
            previous: new NotFoundHttpException('Item "/api/oauth/clients/1" not found.')
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame(
            ['category' => 'graphql', 'code' => 'NOT_FOUND', 'status' => 404],
            $normalized['extensions']
        );
    }

    public function testSupportsNormalization(): void
    {
        $exception = new NotFoundHttpException();
        $error = new Error(message: $this->faker->word(), previous: $exception);

        $this->assertTrue($this->normalizer->supportsNormalization($error));
    }

    public function testSupportsNormalizationWithWrongPreviousType(): void
    {
        $exception = new HttpException($this->faker->numberBetween(200, 500));
        $error = new Error(message: $this->faker->word(), previous: $exception);

        $this->assertFalse($this->normalizer->supportsNormalization($error));
    }

    public function testSupportsNormalizationWithWrongType(): void
    {
        $exception = new NotFoundHttpException();
        $error = new \ApiPlatform\ApiResource\Error(
            $this->faker->word(),
            $this->faker->word(),
            $this->faker->numberBetween(200, 500),
            previous: $exception,
        );

        $this->assertFalse($this->normalizer->supportsNormalization($error));
    }

    public function testGetSupportedTypes(): void
    {
        $expected = [Error::class => true];

        $result = $this->normalizer->getSupportedTypes(null);

        $this->assertEquals($expected, $result);
    }
}
