<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\DomainException;
use ReflectionClass;
use Symfony\Component\Yaml\Yaml;

/**
 * The GraphQL `extensions.status` of a domain exception must equal the status
 * REST reports, and every code must be published in the docs.
 */
final class GraphQlErrorContractTest extends UnitTestCase
{
    private const EXCEPTION_NAMESPACE = 'App\\User\\Domain\\Exception\\';

    public function testGraphQlStatusMapMatchesRestExceptionToStatus(): void
    {
        $graphQl = $this->graphQlStatusMap();

        foreach (['User.yaml', 'EmptyResponse.yaml'] as $resourceFile) {
            $rest = $this->restStatusMap($resourceFile);

            $this->assertSame(
                $this->sorted($rest),
                $this->sorted($graphQl),
                'exceptionToStatus differs from domain_exception_to_status'
            );
        }
    }

    public function testEveryDomainExceptionHasAStatus(): void
    {
        $statuses = $this->graphQlStatusMap();

        foreach ($this->concreteDomainExceptions() as $class) {
            $this->assertArrayHasKey($class, $statuses);
        }
    }

    public function testEveryCodeIsDocumented(): void
    {
        $docs = (string) file_get_contents(
            $this->projectDir() . '/docs/graphql-error-codes.md'
        );

        foreach ($this->concreteDomainExceptions() as $class) {
            $code = (new ReflectionClass($class))
                ->newInstanceWithoutConstructor()
                ->getErrorCode();
            $this->assertStringContainsString('`' . $code . '`', $docs);
        }
    }

    public function testUnlinkMutationRefusalsHaveAStatusAndADocsRow(): void
    {
        $statuses = $this->graphQlStatusMap();
        $docs = (string) file_get_contents(
            $this->projectDir() . '/docs/graphql-error-codes.md'
        );

        $this->assertSame(409, $statuses[LastSignInMethodException::class]);
        $this->assertSame(404, $statuses[SocialIdentityNotFoundException::class]);
        $this->assertStringContainsString(
            '`' . LastSignInMethodException::ERROR_CODE . '`',
            $docs
        );
        $this->assertStringContainsString(
            '`' . SocialIdentityNotFoundException::ERROR_CODE . '`',
            $docs
        );
    }

    /**
     * @return array<string, int>
     */
    private function graphQlStatusMap(): array
    {
        $services = Yaml::parseFile(
            $this->projectDir() . '/config/services.yaml',
            Yaml::PARSE_CUSTOM_TAGS
        );

        return $services['parameters']['domain_exception_to_status'];
    }

    /**
     * @return array<string, int>
     */
    private function restStatusMap(string $resourceFile): array
    {
        $resources = Yaml::parseFile(
            $this->projectDir() . '/config/api_platform/resources/' . $resourceFile
        )['resources'];

        return array_values($resources)[0]['exceptionToStatus'];
    }

    /**
     * @param array<string, int> $map
     *
     * @return array<string, int>
     */
    private function sorted(array $map): array
    {
        ksort($map);

        return $map;
    }

    /**
     * @return array<string>
     */
    private function exceptionFiles(): array
    {
        return glob(
            $this->projectDir() . '/src/User/Domain/Exception/*Exception.php'
        );
    }

    /**
     * The domain exceptions that can be thrown: abstract bases carry no code
     * or status of their own.
     *
     * @return list<class-string<DomainException>>
     */
    private function concreteDomainExceptions(): array
    {
        $classes = [];
        foreach ($this->exceptionFiles() as $file) {
            $class = self::EXCEPTION_NAMESPACE . basename($file, '.php');
            if (
                is_subclass_of($class, DomainException::class)
                && !(new ReflectionClass($class))->isAbstract()
            ) {
                $classes[] = $class;
            }
        }

        return $classes;
    }

    private function projectDir(): string
    {
        return dirname(__DIR__, 3);
    }
}
